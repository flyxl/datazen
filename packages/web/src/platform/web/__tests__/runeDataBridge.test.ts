import { createBackendClient } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createRuneDispatch } from '../../../rune-backend';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';

const namespace = { database: 'main', schema: null, catalog: null, path: [] };
const profile = {
  connectionId: 'profile-a',
  driverId: 'sqlite',
  driverCategory: 'sql',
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
  state: 'ready',
  attachmentState: 'attached',
};
const wirePage = '{"rows":[[9223372036854775807],[null]]}';
const wireQuery =
  '{"output":{"kind":"rows","statementIndex":0,"columns":[{"name":"value","dataType":"BIGINT","nullable":true}],"rows":[[9223372036854775807],[null]]}}';
const wireRead =
  '{"context":{"dbSessionId":"session-a","connectionId":"profile-a"},"filters":[{"value":9223372036854775807}]}';

function queryRequest(
  sql: string,
  generation = 12,
  scope = 'session-a',
  database = 'main',
  tab = 1,
  sink: (bytes: Uint8Array, limit: number) => boolean = () => true,
) {
  return [generation, tab, scope, database, sql, sink];
}

type Opening = {
  dbSessionId: string; driverId: string; defaultDatabase: string | null;
  databases: string[]; catalogs: any[];
};
async function openConnection(
  dispatch: (operation: string, argument: unknown) => Promise<unknown>,
  validate: (opening: Opening) => boolean = () => true,
): Promise<Opening> {
  let opened: Opening | undefined;
  const scope = await dispatch('openConnection', ['profile-a', (fields: unknown[]) => {
    expect(fields).toHaveLength(5);
    const [dbSessionId, driverId, defaultDatabase, databases, rawCatalog] = fields as
      [string, string, string | null, string[], Uint8Array[] | null];
    const catalogs = rawCatalog === null ? [] : rawCatalog.map(block => {
      expect(block).toBeInstanceOf(Uint8Array);
      return JSON.parse(new TextDecoder().decode(block)).output.data;
    });
    opened = { dbSessionId, driverId, defaultDatabase, databases, catalogs };
    return validate(opened);
  }]);
  expect(opened?.dbSessionId).toBe(scope);
  return opened!;
}

type QueryFixture = {
  artifacts: Record<string, readonly string[]>;
  state?: 'failed' | 'cancelled';
  blockAt?: string;
  failAt?: string;
  badCountAt?: string;
};

function setup(
  failure?:
    | 'stale'
    | 'artifactIndex'
    | 'table401'
    | 'tableInvalidUtf8'
    | 'delayQuery'
    | 'deferredCatalog'
    | 'catalogOpaque'
    | 'catalogArtifactIndex'
    | 'closeUnknown'
    | 'delayOpen'
    | 'wrongDatabase'
    | 'wrongOwner',
  currentProfile: () => Record<string, unknown> = () => profile,
  queryFixture?: QueryFixture,
) {
  let cancelled = false;
  let admit = () => {};
  const admission = new Promise<void>((resolve) => {
    admit = resolve;
  });
  const commands: string[] = [];
  const sessions = new Map<string, typeof session>();
  const targets = new Map<string, unknown>();
  const opens: (typeof session)[] = [];
  const executes: string[] = [];
  const closes: string[] = [];
  const cancelledHandles: (typeof session.handle)[] = [];
  const artifactReads: string[] = [];
  const fetcher = vi.fn<typeof fetch>(async (input, init) => {
    const path = String(input).replace('/api/v1', '');
    if (init?.method !== 'GET') {
      expect(init?.credentials).toBe('include');
      expect(new Headers(init?.headers).get('x-dz-csrf-token')).toBe('csrf-fixture');
    }
    const body = typeof init?.body === 'string' ? JSON.parse(init.body) : undefined;
    if (path === '/connections') return Response.json([currentProfile()]);
    if (path === '/connections/profile-a') return Response.json(currentProfile());
    if (path === '/submission-tokens') {
      if (body.operation === 'cancelExecution') cancelledHandles.push(body.handle);
      return Response.json({ idempotencyKey: 'issued-token' });
    }
    if (path === '/sessions' && init?.method === 'POST') {
      const requested = body.initialTarget.namespace;
      expect(body.initialTarget).toEqual({
        connectionId: 'profile-a',
        namespace: { ...namespace, database: requested.database },
        object: null,
      });
      expect(body.owner).toMatchObject({ kind: 'editor', clientInstanceId: 'client-a' });
      const database = failure === 'wrongDatabase' ? 'main' : requested.database;
      const dbSessionId = opens.length === 0 ? 'session-a' : `session-${opens.length + 1}`;
      const opened = {
        ...session,
        configRevision: failure === 'stale' ? '23' : '22',
        observedContext: { namespace: { ...namespace, database } },
        handle: { dbSessionId, runtimeEpoch: `${dbSessionId}-epoch` },
        owner:
          opens.length > 0 && failure === 'wrongOwner'
            ? { ...session.owner, editorSessionId: 'unrelated-editor' }
            : body.owner,
      };
      opens.push(opened);
      if (failure === 'delayOpen' && requested.database === 'archive') await admission;
      sessions.set(dbSessionId, opened);
      return Response.json({ session: opened });
    }
    const segments = path.split('/');
    const sessionId = segments[1] === 'sessions' ? segments[2] : undefined;
    if (sessionId && !segments[3]) {
      const saved = sessions.get(sessionId);
      if (!saved) throw new Error('Queried a retired session');
      return Response.json(saved);
    }
    if (sessionId && segments[3] === 'close') {
      closes.push(sessionId);
      sessions.delete(sessionId);
      return Response.json({
        dbSessionId: sessionId,
        state: 'closed',
        resourceRelease: failure === 'closeUnknown' ? 'unknown' : 'confirmed',
      });
    }
    if (path === '/executions' || (sessionId && segments[3] === 'executions')) {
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
        if (command === 'query') expect(body.call.input.limit).toBe(1000);
        const pinned = sessions.get(sessionId!);
        expect(pinned).toBeDefined();
        expect(body.handle).toEqual(pinned?.handle);
        expect(body.call.input.database).toBe(pinned?.observedContext.namespace.database);
        executes.push(sessionId!);
        if (failure === 'delayQuery') await admission;
      }
      const id =
        command === 'list_catalog' && body.call.input.database === 'archive' ? 'archive' : command;
      if (path === '/executions') targets.set(id, body.target);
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
            : executionId === 'query' && queryFixture?.state ? queryFixture.state : 'succeeded',
        artifactIds: executionId === 'query' && queryFixture ? Object.keys(queryFixture.artifacts) : [executionId],
        resultCompleteness: 'complete',
        ...(targets.has(executionId)
          ? {
              provenance: {
                connectionId: profile.connectionId,
                configRevision: '22',
                requestedTarget: targets.get(executionId),
              },
            }
          : {}),
      });
    }
    if (path.startsWith('/artifacts/')) {
      const artifactId = path.slice('/artifacts/'.length).split('?')[0];
      const blocks = queryFixture?.artifacts[artifactId];
      if (blocks) {
        expect(init?.credentials).toBe('include');
        const index = Number(new URLSearchParams(path.split('?')[1]).get('chunkIndex'));
        const key = `${artifactId}:${index}`;
        artifactReads.push(key);
        expect(Number.isSafeInteger(index) && index >= 0 && index < blocks.length).toBe(true);
        if (queryFixture?.blockAt === key) await admission;
        if (queryFixture?.failAt === key) return Response.json({code:'Unauthenticated',message:'private fixture'}, {status:401});
        return new Response(blocks[index], {headers:{
          'content-type':'application/octet-stream',
          'x-dz-total-chunks': String(queryFixture?.badCountAt === key ? blocks.length + 1 : blocks.length),
          'x-dz-published-chunk-count':String(blocks.length),
        }});
      }
      const database = artifactId === 'archive' ? 'archive' : 'main';
      const data =
        artifactId === 'list_databases'
          ? {
              databases: ['deferredCatalog', 'catalogOpaque', 'catalogArtifactIndex', 'delayOpen', 'wrongDatabase', 'wrongOwner'].includes(
                failure ?? '',
              )
                ? ['main', 'archive']
                : ['main'],
            }
          : {
              database,
              schemas: [database],
              relations: [{ ref: { database, schema: null, name: 't' }, kind: 'table' }],
            };
      const value =
        artifactId === 'query'
          ? wireQuery
          : artifactId === 'archive' && failure === 'catalogOpaque'
            ? 'not-json-and-must-reach-the-Rust-decoder'
            : JSON.stringify({ output: { kind: 'commandResult', data } });
      return new Response(value, {
        headers: {
          'content-type': 'application/octet-stream',
          'x-dz-total-chunks': (artifactId === 'query' && failure === 'artifactIndex') || (artifactId === 'archive' && failure === 'catalogArtifactIndex') ? '0' : '1',
          'x-dz-published-chunk-count': '1',
        },
      });
    }
    if (path === '/table-data/read-sql-previews') {
      expect(init?.body).toBe(wireRead);
      return new Response('{"dataSql":"SELECT exact","countSql":null,"exactCountSql":"COUNT exact","countKind":"exact"}');
    }
    if (path === '/table-data/reads') {
      expect(init?.body).toBe(wireRead);
      if (failure === 'table401')
        return Response.json(
          { code: 'Unauthenticated', message: 'private detail' },
          { status: 401 },
        );
      if (failure === 'tableInvalidUtf8') return new Response(new Uint8Array([0x22, 0xff, 0x22]));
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
    opens,
    executes,
    closes,
    cancelledHandles,
    artifactReads,
  };
}

describe('Rune Web data adapter', () => {
  it('rejects a contradictory or disabled exact profile before any session or command', async () => {
    for (const returned of [{ ...profile, connectionId: 'foreign-profile' }, { ...profile, enabled: false }]) {
      const { dispatch, fetcher, opens, commands } = setup(undefined, () => returned);
      await expect(openConnection(dispatch)).rejects.toThrow('selected connection is unavailable');
      expect(fetcher.mock.calls.map(([url]) => String(url))).toEqual(['/api/v1/connections/profile-a']);
      expect(opens).toHaveLength(0);
      expect(commands).toHaveLength(0);
    }
  });

  it('loads the catalog and forwards unchanged query bytes and exact filter integers', async () => {
    const { dispatch, commands, fetcher } = setup();
    expect(await dispatch('listConnections', undefined)).toEqual([
      { id: 'profile-a', name: 'Fixture', engine: 'sqlite', host: null },
    ]);
    expect((await openConnection(dispatch)).dbSessionId).toBe('session-a');
    const reads = fetcher.mock.calls.filter(([url]) => String(url).includes('/connections'));
    expect(reads.map(([url]) => String(url))).toEqual(['/api/v1/connections', '/api/v1/connections/profile-a']);
    expect(await dispatch('readTable', wireRead)).toEqual(new TextEncoder().encode(wirePage));
    const received: Uint8Array[] = [];
    const result = await dispatch('runQuery', queryRequest('SELECT 9223372036854775807', 12, 'session-a', 'main', 1, (bytes, limit) => {
      expect(limit).toBe(1000);
      received.push(bytes);
      return true;
    }));
    expect(received).toEqual([new TextEncoder().encode(wireQuery)]);
    expect(result).toMatchObject({state:'succeeded', limit:1000, truncated:false});
    expect(result).not.toHaveProperty('chunks');
    expect(commands).toEqual(['list_databases', 'list_catalog', 'query']);
    const before = fetcher.mock.calls.length;
    await expect(dispatch('readTable', wireRead.replace('session-a', 'wrong'))).rejects.toThrow(
      'connection changed',
    );
    expect(fetcher.mock.calls).toHaveLength(before);
    await dispatch('closeSession', '');
    await expect(dispatch('readTable', wireRead)).rejects.toThrow('Open a connection');
  });

  it('delivers each authorized raw block before fetching the next block, without returning a retained array', async () => {
    const blocks = [wireQuery, ...Array.from({length:15}, (_, i) => `${i}:${'x'.repeat(131072)}`)];
    const {dispatch,artifactReads} = setup(undefined, () => profile, {artifacts:{ first: blocks.slice(0,8), second: blocks.slice(8) }});
    await openConnection(dispatch);
    let count = 0, total = 0, largest = 0;
    const result = await dispatch('runQuery', queryRequest('SELECT 1', 12, 'session-a', 'main', 1, (bytes, limit) => {
      expect(limit).toBe(1000);
      expect(artifactReads).toHaveLength(count + 1);
      expect(new TextDecoder().decode(bytes)).toBe(blocks[count++]);
      total += bytes.byteLength;
      largest = Math.max(largest, bytes.byteLength);
      return true;
    }));
    expect(artifactReads).toEqual(['first','second'].flatMap(id => Array.from({length:8}, (_, i) => `${id}:${i}`)));
    expect(count).toBe(16);
    expect(total).toBe(blocks.reduce((sum,b) => sum + new TextEncoder().encode(b).byteLength,0));
    expect(largest).toBe(Math.max(...blocks.map(b => new TextEncoder().encode(b).byteLength)));
    expect(total).toBeGreaterThan(largest * 10);
    expect(result).toMatchObject({state:'succeeded',limit:1000,truncated:false});
    expect(result).not.toHaveProperty('chunks');
    console.info(`incremental fixture: ${count} callbacks, total ${total} bytes, max delivered block ${largest} bytes; no returned array`);
  });

  it('continues all ordered artifact reads after a receiver rejects or throws', async () => {
    for (const reject of [() => false, () => { throw new Error('private receiver error'); }]) {
      const {dispatch,artifactReads} = setup(undefined, () => profile, {artifacts:{ first:[wireQuery,'tail-a'], second:['tail-b'] }});
      await openConnection(dispatch);
      const sink = vi.fn(reject);
      await expect(dispatch('runQuery', queryRequest('SELECT 1', 12, 'session-a', 'main', 1, sink))).resolves.toEqual({state:'succeeded',artifactUnavailable:true});
      expect(sink).toHaveBeenCalledTimes(1);
      expect(artifactReads).toEqual(['first:0','first:1','second:0']);
    }
  });

  it('does not let a privately latched parse failure hide later authorization or index failure', async () => {
    for (const late of [{failAt:'second:0'}, {badCountAt:'first:1'}]) {
      const {dispatch,artifactReads} = setup(undefined, () => profile, {artifacts:{ first:['not JSON','tail-a'], second:['tail-b'] },...late});
      await openConnection(dispatch);
      const sink = vi.fn((_bytes:Uint8Array, _limit:number) => true);
      await expect(dispatch('runQuery', queryRequest('SELECT 1', 12, 'session-a', 'main', 1, sink))).resolves.toEqual({state:'succeeded',artifactUnavailable:true});
      expect(new TextDecoder().decode(sink.mock.calls[0][0])).toBe('not JSON');
      expect(artifactReads).toEqual('failAt' in late ? ['first:0','first:1','second:0'] : ['first:0','first:1']);
      expect(sink).toHaveBeenCalledTimes('failAt' in late ? 2 : 1);
    }
  });

  it('rejects absent or non-function receivers before a query session or execution request', async () => {
    const {dispatch,fetcher,executes} = setup();
    await openConnection(dispatch);
    const before = fetcher.mock.calls.length;
    for (const arg of [queryRequest('SELECT 1').slice(0,5), [...queryRequest('SELECT 1').slice(0,5),null]]) {
      await expect(dispatch('runQuery',arg)).rejects.toThrow('Invalid Rune Web query request.');
    }
    expect(fetcher.mock.calls).toHaveLength(before);
    expect(executes).toHaveLength(0);
  });

  it('does not call the receiver for failed or cancelled terminal execution', async () => {
    for (const state of ['failed','cancelled'] as const) {
      const {dispatch,artifactReads} = setup(undefined, () => profile, {artifacts:{ first:[wireQuery] },state});
      await openConnection(dispatch);
      const sink = vi.fn(() => true);
      await expect(dispatch('runQuery',queryRequest('SELECT 1',12,'session-a','main',1,sink))).resolves.toEqual({state});
      expect(artifactReads).toEqual([]);
      expect(sink).not.toHaveBeenCalled();
    }
  });

  it('keeps reading the authorized tail but never calls the old receiver after its workspace is released', async () => {
    const {dispatch,artifactReads,admit} = setup(undefined, () => profile, {artifacts:{ first:[wireQuery,'tail-a'],second:['tail-b'] },blockAt:'first:1'});
    await openConnection(dispatch);
    const sink = vi.fn(() => true);
    const run = dispatch('runQuery',queryRequest('SELECT 1',12,'session-a','main',1,sink));
    await vi.waitFor(() => expect(artifactReads).toEqual(['first:0','first:1']));
    expect(sink).toHaveBeenCalledTimes(1);
    await dispatch('closeSession','');
    admit();
    await expect(run).rejects.toThrow('session changed');
    expect(sink).toHaveBeenCalledTimes(1);
    expect(artifactReads).toEqual(['first:0','first:1','second:0']);
  });

  it('passes invalid UTF-8 bytes unchanged to the Rust table decoder', async () => {
    const { dispatch } = setup('tableInvalidUtf8');
    await openConnection(dispatch);
    expect(await dispatch('readTable', wireRead)).toEqual(new Uint8Array([0x22, 0xff, 0x22]));
  });

  it('uses the authorized raw preview route exactly once without reading or executing SQL', async () => {
    const { dispatch, commands, fetcher } = setup();
    await openConnection(dispatch);
    const before = fetcher.mock.calls.length;
    const raw = await dispatch('previewTableRead', wireRead);
    expect(raw).toBeInstanceOf(Uint8Array);
    expect(JSON.parse(new TextDecoder().decode(raw as Uint8Array))).toMatchObject({ dataSql: 'SELECT exact', countKind: 'exact' });
    expect(fetcher.mock.calls.slice(before).map(([url]) => String(url))).toEqual([
      '/api/v1/table-data/read-sql-previews',
    ]);
    expect(commands).toEqual(['list_databases', 'list_catalog']);
    const after = fetcher.mock.calls.length;
    for (const shape of ['"rawWhere":"1=1"', '"manualHandle":{}', '"unbounded":true']) {
      await expect(dispatch('previewTableRead', wireRead.slice(0, -1) + ',' + shape + '}'))
        .rejects.toThrow('bound structured page preview');
    }
    await expect(dispatch('previewTableRead', wireRead.replace('session-a', 'wrong'))).rejects.toThrow('connection changed');
    expect(fetcher.mock.calls).toHaveLength(after);
    await dispatch('closeSession', '');
    await expect(dispatch('previewTableRead', wireRead)).rejects.toThrow('Open a connection');
  });

  it.each([undefined, null, 'keyvalue', 'document', 'unknown'])(
    'uses no driver/session call when linked category is not SQL (%s)',
    async (driverCategory) => {
      const { dispatch, fetcher, commands, opens } = setup(undefined, () => ({
        ...profile,
        driverCategory,
      }));
      await expect(openConnection(dispatch)).rejects.toThrow(
        'server-confirmed linked SQL driver',
      );
      expect(fetcher.mock.calls).toHaveLength(1);
      expect(commands).toEqual([]);
      expect(opens).toEqual([]);
    },
  );

  it('returns the exact fresh linked driver identity rather than the displayed snapshot', async () => {
    let current = { ...profile };
    const { dispatch } = setup(undefined, () => current);
    expect(await dispatch('listConnections', undefined)).toEqual([
      { id: 'profile-a', name: 'Fixture', engine: 'sqlite', host: null },
    ]);
    current = { ...current, driverId: 'other-linked-sql' };
    const opened = await openConnection(dispatch);
    expect(opened.driverId).toBe('other-linked-sql');
  });

  it('closes a newly opened session that did not match the catalog revision', async () => {
    const { dispatch, fetcher } = setup('stale');
    await expect(openConnection(dispatch)).rejects.toThrow('connection changed');
    expect(
      fetcher.mock.calls.some(([url]) => String(url).endsWith('/sessions/session-a/close')),
    ).toBe(true);
    await expect(dispatch('readTable', wireRead)).rejects.toThrow('Open a connection');
  });

  it('refuses a missing finalized chunk index and keeps server errors sanitized', async () => {
    const artifact = setup('artifactIndex').dispatch;
    await openConnection(artifact);
    await expect(artifact('runQuery', queryRequest('SELECT 1'))).resolves.toEqual({
      state: 'succeeded',
      artifactUnavailable: true,
    });
    const table = setup('table401').dispatch;
    await openConnection(table);
    await expect(table('readTable', wireRead)).rejects.toThrow('Sign in to DataZen Server');
  });

  it('stops the exact pending generation out of band, without resubmitting SQL', async () => {
    const { dispatch, fetcher, admit, commands, opens, cancelledHandles } = setup('delayQuery');
    await openConnection(dispatch);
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
    expect(cancelledHandles).toEqual([opens[0].handle]);
    expect(fetcher.mock.calls.filter(([url]) => String(url).endsWith('/cancel'))).toHaveLength(1);
    await expect(dispatch('stopQuery', 14)).resolves.toBe(false);
  });

  it('refuses a command bound to another database or lease before a network request', async () => {
    const { dispatch, fetcher } = setup();
    await openConnection(dispatch);
    const before = fetcher.mock.calls.length;
    await expect(dispatch('runQuery', queryRequest('SELECT 1', 15, 'wrong'))).rejects.toThrow(
      'session changed',
    );
    await expect(
      dispatch('runQuery', queryRequest('SELECT 1', 15, 'session-a', 'other')),
    ).rejects.toThrow('session changed');
    expect(fetcher.mock.calls).toHaveLength(before);
  });

  it('loads multi-database catalogs only on exact workspace expansion', async () => {
    const { dispatch, commands, fetcher } = setup('deferredCatalog');
    const reply = await openConnection(dispatch);
    expect(reply.databases).toEqual(['main', 'archive']);
    expect(reply.catalogs).toEqual([]);
    expect(commands).toEqual(['list_databases']);
    const before = fetcher.mock.calls.length;
    await expect(dispatch('readDatabaseCatalog', ['stale-session', 'archive'])).rejects.toThrow(
      'session changed',
    );
    expect(fetcher.mock.calls).toHaveLength(before);
    await expect(dispatch('readDatabaseCatalog', ['session-a', 'absent'])).rejects.toThrow(
      'session changed',
    );
    expect(fetcher.mock.calls).toHaveLength(before);
    const result = async (db: string) => {
      const blocks = await dispatch('readDatabaseCatalog', ['session-a', db]) as Uint8Array[];
      expect(blocks).toHaveLength(1);
      expect(blocks[0]).toBeInstanceOf(Uint8Array);
      // Test-only inspection of the exact raw bytes. Production Web must
      // neither JSON.parse the catalog nor JSON.stringify a wrapper.
      return JSON.parse(new TextDecoder().decode(blocks[0])).output.data;
    };
    const main = await result('main');
    expect(main.database).toBe('main');
    const archive = await result('archive');
    expect(archive.database).toBe('archive');
    expect(archive.relations[0].ref).toEqual({ database: 'archive', schema: null, name: 't' });
    expect(commands).toEqual(['list_databases', 'list_catalog', 'list_catalog']);
  });

  it('hands opaque lazy catalog bytes to Rust unchanged, but refuses a contradictory artifact index', async () => {
    const opaque = setup('catalogOpaque');
    await openConnection(opaque.dispatch);
    const blocks = await opaque.dispatch('readDatabaseCatalog', ['session-a', 'archive']) as Uint8Array[];
    expect(blocks).toHaveLength(1);
    expect(new TextDecoder().decode(blocks[0])).toBe('not-json-and-must-reach-the-Rust-decoder');

    const wrongIndex = setup('catalogArtifactIndex');
    await openConnection(wrongIndex.dispatch);
    await expect(wrongIndex.dispatch('readDatabaseCatalog', ['session-a', 'archive'])).rejects.toThrow();
  });

  it('withdraws only a rejected opening candidate and keeps the previous real lease usable', async () => {
    const { dispatch, opens, closes, executes } = setup();
    const old = await openConnection(dispatch);
    const first = await dispatch('runQuery', queryRequest('SELECT 1', 1, old.dbSessionId));
    expect(first).toMatchObject({ state: 'succeeded' });
    await expect(openConnection(dispatch, () => false)).rejects.toThrow('rejected the candidate');
    expect(opens).toHaveLength(2);
    expect(closes).toEqual([opens[1].handle.dbSessionId]);
    expect(closes).not.toContain(old.dbSessionId);
    await expect(openConnection(dispatch, () => { throw new Error('bad candidate decode'); })).rejects.toThrow('bad candidate decode');
    expect(opens).toHaveLength(3);
    expect(closes).toEqual([opens[1].handle.dbSessionId, opens[2].handle.dbSessionId]);
    expect(await dispatch('runQuery', queryRequest('SELECT 2', 2, old.dbSessionId))).toMatchObject({ state: 'succeeded' });
    expect(executes).toEqual([old.dbSessionId, old.dbSessionId]);
    expect(closes).not.toContain(old.dbSessionId);
  });

  it('reports unconfirmed candidate cleanup without replacing the existing workspace', async () => {
    const { dispatch, opens, closes, executes } = setup('closeUnknown');
    const old = await openConnection(dispatch);
    await expect(openConnection(dispatch, () => false)).rejects.toThrow('cleanup could not be confirmed');
    expect(opens).toHaveLength(2);
    expect(closes).toEqual([opens[1].handle.dbSessionId]);
    expect(await dispatch('runQuery', queryRequest('SELECT 1', 1, old.dbSessionId))).toMatchObject({ state: 'succeeded' });
    expect(executes).toEqual([old.dbSessionId]);
  });

  it('adopts the default seed once, forks exact editor leases, and retires only the closed tab', async () => {
    const { dispatch, opens, executes, closes } = setup('deferredCatalog');
    await openConnection(dispatch);
    const run = (tab: number, database: string, generation: number) =>
      dispatch('runQuery', queryRequest('SELECT 1', generation, 'session-a', database, tab));
    await run(1, 'main', 20);
    await run(2, 'archive', 21);
    await run(1, 'main', 22);
    expect(executes).toEqual(['session-a', 'session-2', 'session-a']);
    expect(opens.map((value) => value.observedContext.namespace.database)).toEqual([
      'main',
      'archive',
    ]);
    expect(opens[0].owner.editorSessionId).not.toEqual(opens[1].owner.editorSessionId);
    await expect(dispatch('retireQueryTab', ['stale-scope', 1])).resolves.toBe(false);
    expect(closes).toEqual([]);
    await expect(dispatch('retireQueryTab', ['session-a', 1])).resolves.toBe(true);
    expect(closes).toEqual(['session-a']);
    expect(await dispatch('readTable', wireRead)).toEqual(new TextEncoder().encode(wirePage));
    await run(3, 'main', 23);
    await run(2, 'main', 24);
    expect(executes).toEqual(['session-a', 'session-2', 'session-a', 'session-3', 'session-4']);
    expect(new Set(opens.map((value) => value.owner.editorSessionId)).size).toBe(4);
    expect(closes).toEqual(['session-a', 'session-2']);
    await dispatch('closeSession', '');
    expect(closes.sort()).toEqual(['session-2', 'session-3', 'session-4', 'session-a']);
  });

  it('stops before submission while an alternate database lease is opening', async () => {
    const { dispatch, opens, executes, closes, cancelledHandles, admit } = setup('delayOpen');
    await openConnection(dispatch);
    const run = dispatch('runQuery', queryRequest('SELECT 1', 25, 'session-a', 'archive', 2));
    await vi.waitFor(() => expect(opens).toHaveLength(2));
    await expect(dispatch('stopQuery', 24)).resolves.toBe(false);
    await expect(dispatch('stopQuery', 25)).resolves.toBe(true);
    admit();
    await expect(run).resolves.toEqual({ state: 'cancelled' });
    expect(executes).toEqual([]);
    expect(cancelledHandles).toEqual([]);
    expect(closes).toEqual(['session-2']);
    await dispatch('runQuery', queryRequest('SELECT 1', 26));
    expect(executes).toEqual(['session-a']);
  });

  it('refuses an alternate lease resolved to the wrong database or a different owner', async () => {
    for (const failure of ['wrongDatabase', 'wrongOwner'] as const) {
      const { dispatch, executes, closes } = setup(failure);
      await openConnection(dispatch);
      await expect(
        dispatch('runQuery', queryRequest('SELECT 1', 27, 'session-a', 'archive', 2)),
      ).rejects.toThrow('session changed');
      expect(executes).toEqual([]);
      // A wrong-owner receipt is not ours to close. A newly owned wrong-DB lease is.
      expect(closes).toEqual(failure === 'wrongOwner' ? [] : ['session-2']);
      await dispatch('runQuery', queryRequest('SELECT 1', 28));
      expect(executes).toEqual(['session-a']);
    }
  });
});
