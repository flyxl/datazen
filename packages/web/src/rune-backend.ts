import {
  ApiError,
  toCounter,
  toId,
  type BackendClient,
  type CommandCall,
  type ExecutionView,
  type NamespaceTarget,
  type ProfileView,
  type SessionView,
} from '@datazen/backend-client';

const RESULT_ROWS = 1000;
const EXECUTION_TIMEOUT_MS = 60_000;

export type RuneDispatch = (operation: string, argument: string) => Promise<unknown>;

type RawTableRead = (request: string) => Promise<string>;

async function waitForExecution(client: BackendClient, id: ExecutionView['executionId']) {
  const deadline = performance.now() + EXECUTION_TIMEOUT_MS;
  do {
    const view = await client.getExecution(id);
    if (view.executionId !== id) throw new Error('Execution identity mismatch.');
    if (view.state === 'succeeded') return view;
    if (view.state === 'failed' || view.state === 'cancelled') {
      throw new Error(`Query ${view.state} (${view.errorCode ?? 'outcome unavailable'}).`);
    }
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
  profile: ProfileView,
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

async function readCatalogs(client: BackendClient, profile: ProfileView) {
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
  const catalogs: unknown[] = [];
  for (const database of databases as string[]) {
    const catalog = await readCatalogCommand(client, profile, database, {
      command: 'list_catalog',
      input: { database, schema: null },
    });
    if ((catalog as { database?: unknown } | null)?.database !== database) {
      throw new Error('The server returned a different database catalog.');
    }
    catalogs.push(catalog);
  }
  return catalogs;
}

export function createRuneDispatch(
  client: BackendClient,
  clientInstanceId: string,
  readTableData: RawTableRead,
): RuneDispatch {
  let active: SessionView | undefined;
  let tail: Promise<unknown> = Promise.resolve();

  async function close(session: SessionView) {
    try {
      await client.closeSession({ handle: session.handle, mode: 'rollbackAndClose' });
    } catch {
      // A page can disappear mid-request. The server still owns idle reclamation.
    }
  }

  async function dispatch(operation: string, argument: string): Promise<unknown> {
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
        const profiles = await client.listConnections();
        const profile = profiles.find(
          (candidate) => candidate.enabled && candidate.connectionId === argument,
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
        const catalogs = await readCatalogs(client, profile);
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
        const previous = active;
        active = session;
        if (previous) await close(previous);
        return JSON.stringify({ dbSessionId: session.handle.dbSessionId, catalogs });
      }
      case 'readTable': {
        if (!active) throw new Error('Open a connection before reading a table.');
        const request = JSON.parse(argument) as {
          context?: { connectionId?: unknown; dbSessionId?: unknown };
        };
        if (
          request.context?.connectionId !== active.connectionId ||
          request.context?.dbSessionId !== active.handle.dbSessionId
        ) {
          throw new Error('The selected table connection changed. Reopen the table.');
        }
        // Use the original JSON bytes, not the JS-parsed copy, for arbitrary i64 filters.
        return readTableData(argument);
      }
      case 'runQuery': {
        if (!active) throw new Error('Open a connection before running a query.');
        // Refresh the revision before each execution. A query can update observed context.
        const session = await client.getSession(active.handle);
        const token = await client.issueSubmissionToken('executeInSession', session.handle, {
          connectionId: session.connectionId,
          owner: session.owner,
        });
        const started = performance.now();
        const receipt = await client.executeInSession(
          {
            handle: session.handle,
            expectedContextRevision: session.contextRevision,
            call: {
              command: 'query',
              input: { sql: argument, readOnly: true, limit: RESULT_ROWS },
            },
            idempotencyKey: token.idempotencyKey,
          },
          token,
        );
        const execution = await waitForExecution(client, receipt.executionId);
        const chunks: Uint8Array[] = [];
        for await (const bytes of readChunks(client, execution)) chunks.push(bytes);
        return {
          chunks,
          truncated: execution.resultCompleteness === 'truncated',
          limit: RESULT_ROWS,
          elapsedMs: Math.round(performance.now() - started),
        };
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
    const next = tail.then(() => dispatch(operation, argument));
    tail = next.catch(() => undefined);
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
