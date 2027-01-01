import {
  ApiError,
  toCounter,
  toId,
  type BackendClient,
  type CommandCall,
  type ExecutionReceipt,
  type ExecutionView,
  type NamespaceTarget,
  type ProfileView,
  type SessionView,
} from '@datazen/backend-client';
import { waitForRuneQuery } from './rune-execution-events';

const RESULT_ROWS = 1000;
const EXECUTION_TIMEOUT_MS = 60_000;

export type RuneDispatch = (operation: string, argument: unknown) => Promise<unknown>;

interface RunningQuery {
  generation: number;
  session: SessionView;
  receipt: Promise<{ receipt: ExecutionReceipt; scope: SessionView }>;
  stop?: Promise<boolean>;
}

function isCounter(value: unknown): value is number {
  return (
    typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value <= 0xffff_ffff
  );
}

function stringArgument(value: unknown): string {
  if (typeof value === 'string') return value;
  throw new Error('Invalid Rune Web request.');
}

function databaseOf(session: SessionView): string | null {
  return session.observedContext.namespace.database;
}

type RawTableRead = (request: string) => Promise<string>;

async function waitForExecution(client: BackendClient, id: ExecutionView['executionId']) {
  const deadline = performance.now() + EXECUTION_TIMEOUT_MS;
  do {
    const view = await client.getExecution(id);
    if (view.executionId !== id) throw new Error('Execution identity mismatch.');
    if (view.state === 'succeeded' || view.state === 'failed' || view.state === 'cancelled')
      return view;
    await new Promise<void>((resolve) => setTimeout(resolve, 200));
  } while (performance.now() < deadline);
  throw new Error('The server did not confirm a query result within 60 seconds.');
}

async function* readChunks(client: BackendClient, execution: ExecutionView) {
  for (const artifactId of execution.artifactIds) {
    let count = 1;
    for (let index = 0; index < count; index++) {
      const chunkIndex = toCounter(index);
      if (chunkIndex === undefined) throw new Error('Invalid result chunk index.');
      const chunk = await client.readArtifact({ artifactId, chunkIndex });
      if (chunk.artifactId !== artifactId || Number(chunk.chunkIndex) !== index) {
        throw new Error('The server returned a different result chunk.');
      }
      if (index === 0) {
        const total = Number(chunk.totalChunks ?? chunk.publishedChunkCount);
        if (!Number.isSafeInteger(total) || total < 1) {
          throw new Error('The server did not publish a complete result index.');
        }
        count = total;
      }
      const reported = Number(chunk.totalChunks ?? chunk.publishedChunkCount);
      if (reported !== count) throw new Error('The server changed the published result index.');
      yield chunk.bytes;
    }
  }
}

async function readCatalogCommand(
  client: BackendClient,
  profile: Pick<ProfileView, 'connectionId' | 'configRevision'>,
  database: string | null,
  call: CommandCall,
) {
  const namespace: NamespaceTarget = { database, schema: null, catalog: null, path: [] };
  const token = await client.issueSubmissionToken('executeAtTarget', null);
  const receipt = await client.executeAtTarget(
    {
      target: { connectionId: profile.connectionId, namespace, object: null },
      expectedConfigRevision: profile.configRevision,
      call,
      idempotencyKey: token.idempotencyKey,
    },
    token,
  );
  const execution = await waitForExecution(client, receipt.executionId);
  if (execution.state !== 'succeeded') throw new Error('The database catalog could not be read.');
  if (execution.resultCompleteness === 'truncated')
    throw new Error('The database catalog was incomplete.');
  const decoder = new TextDecoder('utf-8', { fatal: true });
  for await (const bytes of readChunks(client, execution)) {
    // Only metadata is parsed in JS: SQL/table row payloads go straight to Rust.
    let chunk: { output?: { kind?: string; data?: unknown } };
    try {
      chunk = JSON.parse(decoder.decode(bytes));
    } catch {
      throw new Error('The server returned an invalid database catalog.');
    }
    if (chunk?.output?.kind === 'commandResult') return chunk.output.data;
  }
  throw new Error('The server did not publish a database catalog.');
}

async function readDatabaseNames(client: BackendClient, profile: ProfileView): Promise<string[]> {
  const listing = await readCatalogCommand(client, profile, null, {
    command: 'list_databases',
    input: {},
  });
  const databases = (listing as { databases?: unknown } | null)?.databases;
  if (
    !Array.isArray(databases) ||
    !databases.every((name) => typeof name === 'string' && name.length > 0) ||
    new Set(databases).size !== databases.length
  ) {
    throw new Error('The server returned an invalid database list.');
  }
  return databases;
}

async function readDatabaseCatalog(
  client: BackendClient,
  binding: Pick<ProfileView, 'connectionId' | 'configRevision'>,
  database: string,
) {
  const catalog = await readCatalogCommand(client, binding, database, {
    command: 'list_catalog',
    input: { database, schema: null },
  });
  if ((catalog as { database?: unknown } | null)?.database !== database) {
    throw new Error('The server returned a different database catalog.');
  }
  return catalog;
}

export function createRuneDispatch(
  client: BackendClient,
  clientInstanceId: string,
  readTableData: RawTableRead,
): RuneDispatch {
  let active: SessionView | undefined;
  let tail: Promise<unknown> = Promise.resolve();
  let running: RunningQuery | undefined;

  async function close(session: SessionView) {
    try {
      await client.closeSession({ handle: session.handle, mode: 'rollbackAndClose' });
    } catch {
      // A page can disappear mid-request. The server still owns idle reclamation.
    }
  }

  async function runQuery(argument: unknown): Promise<unknown> {
    if (!active) throw new Error('Open a connection before running a query.');
    if (running) throw new Error('A query is still running.');
    if (!Array.isArray(argument) || argument.length !== 4)
      throw new Error('Invalid Rune Web query request.');
    const [generation, dbSessionId, database, sql] = argument;
    if (
      !isCounter(generation) ||
      typeof database !== 'string' ||
      !database ||
      typeof sql !== 'string' ||
      !sql.trim()
    )
      throw new Error('Invalid Rune Web query request.');
    const opened = active;
    if (dbSessionId !== opened.handle.dbSessionId || database !== databaseOf(opened))
      throw new Error('The selected query session changed. Reopen the query.');
    const started = performance.now();
    const receipt = (async () => {
      const current = await client.getSession(opened.handle);
      if (
        active !== opened ||
        current.connectionId !== opened.connectionId ||
        current.configRevision !== opened.configRevision ||
        current.handle.dbSessionId !== dbSessionId ||
        current.handle.runtimeEpoch !== opened.handle.runtimeEpoch ||
        current.owner.kind !== 'editor' ||
        opened.owner.kind !== 'editor' ||
        current.owner.clientInstanceId !== opened.owner.clientInstanceId ||
        current.owner.editorSessionId !== opened.owner.editorSessionId ||
        databaseOf(current) !== database
      )
        throw new Error('The selected query session changed. Reopen the query.');
      const token = await client.issueSubmissionToken('executeInSession', current.handle, {
        connectionId: current.connectionId,
        owner: current.owner,
      });
      if (active !== opened)
        throw new Error('The selected query session changed. Reopen the query.');
      const receipt = await client.executeInSession(
        {
          handle: current.handle,
          expectedContextRevision: current.contextRevision,
          call: { command: 'query', input: { sql, database, readOnly: true, limit: RESULT_ROWS } },
          idempotencyKey: token.idempotencyKey,
        },
        token,
      );
      return { receipt, scope: current };
    })();
    const query = { generation, session: opened, receipt };
    running = query;
    try {
      const { receipt: accepted, scope } = await receipt;
      if (active !== opened)
        throw new Error('The selected query session changed. Reopen the query.');
      const execution = await waitForRuneQuery(client, accepted, scope, EXECUTION_TIMEOUT_MS);
      if (active !== opened)
        throw new Error('The selected query session changed. Reopen the query.');
      if (execution.state !== 'succeeded') return { state: execution.state };
      const chunks: Uint8Array[] = [];
      try {
        for await (const bytes of readChunks(client, execution)) chunks.push(bytes);
      } catch {
        // SQL was observed terminal even if the artifact could not be read.
        return { state: 'succeeded', artifactUnavailable: true };
      }
      if (active !== opened)
        throw new Error('The selected query session changed. Reopen the query.');
      return {
        state: execution.state,
        chunks,
        truncated: execution.resultCompleteness === 'truncated',
        limit: RESULT_ROWS,
        elapsedMs: Math.round(performance.now() - started),
      };
    } finally {
      if (running === query) running = undefined;
    }
  }

  async function stopQuery(generation: unknown): Promise<boolean> {
    const query = running;
    if (!query || query.generation !== generation) return false;
    if (query.stop) return query.stop;
    const stopping = (async () => {
      const {
        receipt: { executionId },
      } = await query.receipt;
      const { handle, owner, connectionId } = query.session;
      const token = await client.issueSubmissionToken('cancelExecution', handle, {
        owner,
        connectionId,
      });
      const result = await client.cancelExecution(executionId, token);
      return result.executionId === executionId && result.disposition !== 'unsupported';
    })();
    query.stop = stopping;
    try {
      return await stopping;
    } finally {
      delete query.stop;
    }
  }

  async function dispatch(operation: string, argument: unknown): Promise<unknown> {
    switch (operation) {
      case 'listConnections': {
        const profiles = await client.listConnections();
        return JSON.stringify(
          profiles
            .filter((profile) => profile.enabled)
            .map((profile) => ({
              id: profile.connectionId,
              name: profile.name,
              engine: profile.driverId,
              host:
                typeof profile.publicOptions.host === 'string' ? profile.publicOptions.host : null,
            })),
        );
      }
      case 'openConnection': {
        const connectionId = stringArgument(argument);
        const profiles = await client.listConnections();
        const profile = profiles.find(
          (candidate) => candidate.enabled && candidate.connectionId === connectionId,
        );
        if (!profile)
          throw new Error('The selected connection is unavailable. Refresh the connection list.');
        const instance = toId(clientInstanceId);
        const editor = toId(crypto.randomUUID());
        if (!instance || !editor) throw new Error('The server did not provide an editor identity.');
        const owner = {
          kind: 'editor',
          clientInstanceId: instance,
          editorSessionId: editor,
        } as const;
        const initialTarget = {
          connectionId: profile.connectionId,
          namespace: profile.initialNamespace,
          object: null,
        };
        const databases = await readDatabaseNames(client, profile);
        const token = await client.issueSubmissionToken('openSession', null, {
          connectionId: profile.connectionId,
          owner,
        });
        const { session } = await client.openSession(
          {
            initialTarget,
            owner,
            idempotencyKey: token.idempotencyKey,
          },
          token,
        );
        if (
          session.connectionId !== profile.connectionId ||
          session.configRevision !== profile.configRevision
        ) {
          await close(session);
          throw new Error(
            'The connection changed while opening its catalog. Refresh and try again.',
          );
        }
        const defaultDatabase = databaseOf(session);
        let catalogs: unknown[] = [];
        try {
          if (defaultDatabase !== null && databases.includes(defaultDatabase)) {
            catalogs = [await readDatabaseCatalog(client, session, defaultDatabase)];
          }
        } catch (error) {
          await close(session);
          throw error;
        }
        const previous = active;
        active = session;
        if (previous) await close(previous);
        return JSON.stringify({
          dbSessionId: session.handle.dbSessionId,
          defaultDatabase,
          databases,
          catalogs,
        });
      }
      case 'readDatabaseCatalog': {
        const session = active;
        if (
          !session ||
          !Array.isArray(argument) ||
          argument.length !== 2 ||
          argument[0] !== session.handle.dbSessionId ||
          typeof argument[1] !== 'string' ||
          !argument[1]
        ) {
          throw new Error('The database catalog session changed. Reopen the connection.');
        }
        const catalog = await readDatabaseCatalog(client, session, argument[1]);
        if (active !== session)
          throw new Error('The database catalog session changed. Reopen the connection.');
        return JSON.stringify(catalog);
      }
      case 'readTable': {
        if (!active) throw new Error('Open a connection before reading a table.');
        const body = stringArgument(argument);
        const request = JSON.parse(body) as {
          context?: { connectionId?: unknown; dbSessionId?: unknown };
        };
        if (
          request.context?.connectionId !== active.connectionId ||
          request.context?.dbSessionId !== active.handle.dbSessionId
        ) {
          throw new Error('The selected table connection changed. Reopen the table.');
        }
        // Use the original JSON bytes, not the JS-parsed copy, for arbitrary i64 filters.
        return readTableData(body);
      }
      case 'closeSession': {
        const previous = active;
        active = undefined;
        if (previous) await close(previous);
        return null;
      }
      default:
        throw new Error('This operation is unavailable in Rune Web.');
    }
  }

  return (operation, argument) => {
    const next =
      operation === 'runQuery'
        ? runQuery(argument)
        : operation === 'stopQuery'
          ? stopQuery(argument)
          : tail.then(() => dispatch(operation, argument));
    // The workspace queue must not delay an active query's Stop request.
    if (operation !== 'runQuery' && operation !== 'stopQuery') tail = next.catch(() => undefined);
    return next.catch((error: unknown) => {
      if (error instanceof ApiError) {
        // Use the stable error code. Server/driver diagnostics can contain private details.
        const message =
          error.code === 'Unauthenticated'
            ? 'Sign in to DataZen Server and reload Rune Web.'
            : `The server rejected the request (${error.code}).`;
        throw new Error(message);
      }
      throw error;
    });
  };
}
